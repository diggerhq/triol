// SPDX-License-Identifier: Apache-2.0
import SwiftUI
public func hierarchyStride() -> Int { MemoryLayout<HierarchicalShapeStyle>.stride }
public func hierarchySize() -> Int { MemoryLayout<HierarchicalShapeStyle>.size }
