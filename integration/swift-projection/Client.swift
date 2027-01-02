// SPDX-License-Identifier: Apache-2.0
final class ProbeBox {
    var marker: Int
    init(_ marker: Int) { self.marker = marker }
}
@_silgen_name("project_box")
func projectBox(_ x: ProbeBox) -> ProbeBox

@inline(never)
func check(_ x: ProbeBox) -> Int32 {
    let projected = projectBox(x)
    guard projected === x else { return 8 }
    projected.marker += 1
    return x.marker == 43 ? 37 : 9
}
@_cdecl("verify_projection")
public func verifyProjection() -> Int32 { check(ProbeBox(42)) }
