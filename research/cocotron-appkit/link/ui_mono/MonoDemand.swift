// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public func monoDemand<V: View>(_ content: V, _ enabled: Bool) -> some View {
    content.monospaced(enabled)
}
