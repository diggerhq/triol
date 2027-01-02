// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import LeafPaint
import Glibc

let dir = CommandLine.arguments[1]
let out = CommandLine.arguments[2]
let faces = Faces(regular: dir + "/DejaVuSans.ttf", bold: dir + "/DejaVuSans-Bold.ttf",
                  mono: dir + "/DejaVuSansMono.ttf", monoBold: dir + "/DejaVuSansMono-Bold.ttf")
func frame<V: View>(_ view: V, _ w: Int32 = 96, _ h: Int32 = 40, dark: Bool = false) -> [UInt8] {
    var env = EnvironmentValues()
    env.colorScheme = dark ? .dark : .light
    return PaintedFrame.render(view, environment: env, width: w, height: h, faces: faces)!.bytes
}

func pixel(_ data: [UInt8], _ x: Int, _ y: Int) -> [UInt8] {
    let i = 4 * (96 * y + x)
    return Array(data[i..<(i + 4)])
}

let layer = Color.red.opacity(0.5).frame(width: 14, height: 9).offset(x: -2, y: 3)
let composite = frame(ZStack(alignment: .topLeading) { TupleView((Color.blue, layer)) })
for y in 0..<40 {
    for x in 0..<96 {
        let inside = x < 12 && (3..<12).contains(y)
        precondition(pixel(composite, x, y) == (inside ? [128,0,127,255] : [0,0,255,255]))
    }
}
precondition(pixel(frame(layer), 1, 4) == [128,0,0,128])
let word = Text("A").font(.title)
let styled = word.foregroundColor(.red) + word.bold().foregroundColor(.blue)
let ink = frame(styled)
let dark = frame(word, dark: true)
let light = frame(word)
var red = 0, blue = 0, soft = 0
for y in 0..<40 {
    for x in 0..<96 {
        let p = pixel(ink, x, y)
        if p[0] > 0 { red += 1; precondition(x < 16 && p[0] == p[3]) }
        if p[2] > 0 { blue += 1; precondition(x >= 15 && p[2] == p[3]) }
        if (1...254).contains(p[3]) { soft += 1 }
        let a = pixel(light, x, y)[3]
        precondition(pixel(light,x,y) == [0,0,0,a] && pixel(dark,x,y) == [a,a,a,a])
    }
}
precondition(red > 40 && blue > red && soft > 15)
precondition(frame(word.bold()) != light && frame(word.monospacedDigit()) != light)
precondition(frame(word.offset(x: 100)) == frame(Color.clear))
precondition(frame(Text("A B")) != frame(Text("AB")))
let missing = Faces(regular: "", bold: "", mono: "", monoBold: "")
precondition(PaintedFrame.render(word, environment: .init(), width: 96, height: 40, faces: missing) == nil)
precondition(PaintedFrame.render(Text("a\nb"), environment: .init(), width: 96, height: 40, faces: faces) == nil)
precondition(PaintedFrame.render(word, environment: .init(), width: 4097, height: 40, faces: faces) == nil)
let first = frame(scene(false), 416, 184)
let second = frame(scene(true), 416, 184)
precondition(first != second && first == frame(scene(false), 416, 184))
for (name, bytes) in [("first", first), ("second", second)] {
    let file = fopen(out + "/" + name + ".rgba", "wb")!
    precondition(bytes.withUnsafeBytes { fwrite($0.baseAddress, 1, bytes.count, file) } == bytes.count)
    precondition(fclose(file) == 0)
}
print("PASS all 3840 composite pixels, glyph coverage", red, blue, "partial", soft, "and changed frames")
