// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import Combine

// The pinned client instantiates these types in place. Keep constructors
// out of the demand measurement. Host.swift exercises their behavior.
public func lifecycleDemand<V: View, T: Equatable, P: Publisher>(
    _ view: SubscriptionView<P, ModifiedContent<ModifiedContent<V, _AppearanceActionModifier>, _ValueActionModifier<T>>>
) -> some View where P.Failure == Never {
    view
}
