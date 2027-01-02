// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public struct AccessDemand<V: View> {
    public let modifier: AccessibilityAttachmentModifier
    public let behavior: AccessibilityChildBehavior
    public let traits: AccessibilityTraits
    public var erased: any ViewModifier { modifier }
    public func build(_ view: V, _ key: LocalizedStringKey, _ text: String,
                      _ action: @escaping (AccessibilityAdjustmentDirection) -> Void) -> some View {
        view.accessibilityLabel(key).accessibilityHint(key).accessibilityValue(key)
            .accessibilityLabel(text).accessibilityHint(text).accessibilityValue(text)
            .accessibilityAddTraits(.isButton).accessibilityAdjustableAction(action)
            .accessibilityElement(children: .contain).accessibilityHidden(false)
            .accessibilityElement(children: .ignore).accessibilityLabel(text)
            .accessibilityElement(children: .combine).accessibilityAddTraits(.isStaticText)
            .accessibilityAddTraits(.updatesFrequently)
    }
}
