// SPDX-License-Identifier: Apache-2.0
import HostingKit
#if canImport(ObjectiveC)
import ObjectiveC
#endif

final class Minimal: NSView {
    var topDown = false
    override var isFlipped: Bool { topDown }
}
