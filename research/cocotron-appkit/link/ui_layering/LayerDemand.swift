// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
import SwiftUI
#if os(macOS)
import ColorKit
#else
import struct Foundation.CGPoint
#endif

public struct LayerDemand<V: View, D: View> {
    public let opacity: _OpacityEffect
    public let hidden: _HiddenModifier
    public let hits: _AllowsHitTestingModifier
    public let position: _PositionLayout
    public let fixed: _FixedSizeLayout
    public let ratio: _AspectRatioLayout
    public let overlay: _OverlayModifier<D>
    public let background: _BackgroundModifier<D>
    public var erased: [any ViewModifier] { [opacity, hidden, hits, position, fixed, ratio, overlay, background] }
    // Ghostty inlines every other helper; only the point form stays out of line.
    public func build(_ view: V, _ point: CGPoint) -> some View { view.position(point) }
}
