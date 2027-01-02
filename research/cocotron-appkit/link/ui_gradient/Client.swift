// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
@_spi(Tirol) import SwiftUI

func point(_ x: Double, _ y: Double) -> GradientSample {
    GradientSample(x: x, y: y, width: 200, height: 100)!
}

// Encode the expected red channel to compare with analytic linear-light fractions.
func check(_ color: Color.Components?, _ expected: Double) {
    let reference = Color(.sRGBLinear, white: expected).resolved(in: .light)!
    precondition(abs(color!.red - reference.red) < 1e-10)
}

let origin = UnitPoint(x: 0, y: 0)
let center = UnitPoint(x: 0.5, y: 0.5)
let corner = UnitPoint(x: 1, y: 1)
precondition(MemoryLayout<UnitPoint>.size == 16 && MemoryLayout<Angle>.size == 8)
precondition(MemoryLayout<Gradient>.size == 8)
precondition(MemoryLayout<LinearGradient>.size == 40)
precondition(MemoryLayout<RadialGradient>.size == 40)
precondition(MemoryLayout<AngularGradient>.size == 40)
precondition(GradientSample(x: 0, y: 0, width: 0, height: 10) == nil)
precondition(GradientSample(x: .nan, y: 0, width: 10, height: 10) == nil)
precondition(Gradient(colors: []).sample(0.5, in: .light) == nil)
let semantic = Gradient(colors: [.primary])
check(semantic.sample(0.2, in: .light), 0)
check(semantic.sample(0.8, in: .dark), 1)
let ramp = Gradient(colors: [.black, .white])
check(ramp.sample(-1, in: .light), 0)
check(ramp.sample(2, in: .light), 1)
precondition(ramp.sample(.infinity, in: .light) == nil)
let stops = Gradient(colors: [.black, .white, .black])
check(stops.sample(0.5, in: .light), 1)
check(stops.sample(0.75, in: .light), 0.5)
let fade = Gradient(colors: [.red.opacity(0), .blue]).sample(0.5, in: .light)!
precondition(fade.red == 0 && abs(fade.blue - 1) < 1e-10 && fade.opacity == 0.5)
let clear = Gradient(colors: [.clear, .clear]).sample(0.4, in: .light)!
precondition(clear.opacity == 0 && clear.red == 0)

let line = LinearGradient(gradient: ramp, startPoint: origin, endPoint: corner)
check(line.sample(point(100, 0)), 0.4)
check(line.sample(point(-1, -1)), 0)
check(LinearGradient(gradient: ramp, startPoint: center, endPoint: center).sample(point(0, 0)), 1)
@MainActor func radial(_ start: CGFloat, _ end: CGFloat) -> RadialGradient {
    RadialGradient(gradient: ramp, center: center, startRadius: start, endRadius: end)
}
check(radial(10, 30).sample(point(112, 66)), 0.5)
check(radial(30, 10).sample(point(115, 50)), 0.75)
check(radial(10, 10).sample(point(109, 50)), 0)
check(radial(10, 10).sample(point(110, 50)), 1)
precondition(radial(-1, 10).sample(point(1, 1)) == nil)
let sweep = AngularGradient(gradient: ramp, center: center)
check(sweep.sample(point(130, 50)), 0)
check(sweep.sample(point(100, 80)), 0.25)
check(sweep.sample(point(70, 50)), 0.5)
check(sweep.sample(point(100, 20)), 0.75)
let rotated = AngularGradient(gradient: ramp, center: center, angle: Angle(degrees: 450))
check(rotated.sample(point(130, 50)), 0.75)
check(rotated.sample(point(100, 50)), 0)
check(rotated.sample(point(100, 80)), 0)
print("PASS stops, premultiplied interpolation, geometry and boundary cases")
