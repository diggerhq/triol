// SPDX-License-Identifier: Apache-2.0
import SwiftUI

// Binds the compositing imports as Ghostty's inlined helpers do: stored
// effects name their descriptors, and erasing them to ViewModifier brings
// the conformances (a descriptor for the generic mask effect).
public struct CompositingDemand<M: View> {
    public let group: _CompositingGroupEffect
    public let blend: _BlendModeEffect
    public let blur: _BlurEffect
    public let rotation: _RotationEffect
    public let shadow: _ShadowEffect
    public let mask: _MaskEffect<M>
    public var erased: [any ViewModifier] { [rotation, shadow, mask] }
}
