// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if OVERLAY
import OverlayABI
#else
import GeometryABI
#endif

@inline(never)
public func scale(_ value: CGFloat) -> CGFloat { value * CGFloat(1.5) }

@inline(never)
func identity<T>(_ type: T.Type) -> Bool {
    let any: Any = [CGFloat(3.25)]
    return (any as? [T])?.first is CGFloat
}

@_cdecl("checkGeometry")
public func checkGeometry(_ input: Double) -> Int32 {
    guard MemoryLayout<CGFloat>.size == 8, MemoryLayout<CGFloat>.stride == 8,
          MemoryLayout<CGFloat>.alignment == 8,
          MemoryLayout<CGRect>.size == 32 else { return 1 }
    guard conversions() else { return 2 }
    guard identity(CGFloat.self), !identity(Double.self) else { return 3 }
    let value = scale(CGFloat(input))
    guard value.native == 6.375 else { return 4 }
    let rect = CGRectMake(value, CGFloat(-2.5), CGFloat(45), CGFloat(17))
    let inner = CGRectInset(rect, CGFloat(1.25), CGFloat(0.5))
    guard inner.origin.x.native == 7.625, inner.origin.y.native == -2,
          inner.size.width.native == 42.5, inner.size.height.native == 16,
          CGRectGetMaxX(inner).native == 50.125 else { return 5 }
    guard scale(CGFloat(-0.0)).native.bitPattern == (-0.0 as Double).bitPattern,
          scale(CGFloat(Double.nan)).isNaN else { return 6 }
    return 0
}
