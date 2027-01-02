// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import LeafPaint

import HostingKit

// Exercise construction and invalidation from a separate ARM64 client.
public func makeHost(_ faces: Faces) -> NSView {
    let view = PaintHost(rootView: scene(false))
    view.faces = faces
    view.rootView = scene(true)
    return view
}
