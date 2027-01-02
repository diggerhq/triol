// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public func selectionDemand<V: View>(_ content: V) -> some View {
    content.textSelection(.enabled)
}
