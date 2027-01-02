// SPDX-License-Identifier: Apache-2.0
// Match corresponding points on the target and viewport. Without an anchor
// move the shortest distance that reveals the target (or fills the viewport).
func scrollOffset(_ current: Double, extent: Double, viewport: Double,
                  start: Double, length: Double, anchor: Double?) -> Double {
    let limit = max(0, extent - viewport)
    let end = start + length - viewport
    let desired: Double
    if let anchor {
        guard anchor.isFinite else { return current }
        desired = start + (length - viewport) * anchor
    } else {
        desired = min(max(current, min(start, end)), max(start, end))
    }
    return min(limit, max(0, desired))
}
