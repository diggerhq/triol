// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import struct Foundation.URL
import struct UniformTypeIdentifiers.UTType
import ColorKit
import HostingKit

public struct Destination: DropDelegate {
    public init(types: [UTType], accept: @escaping (CGPoint, [NSItemProvider]) -> Bool,
                hover: @escaping (Bool, CGPoint) -> Void) {
        self.types = types
        self.accept = accept
        self.hover = hover
    }
    public let types: [UTType]
    public let accept: (CGPoint, [NSItemProvider]) -> Bool
    public let hover: (Bool, CGPoint) -> Void
    public func dropEntered(info: DropInfo) { hover(true, info.location) }
    public func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: info.hasItemsConforming(to: types) ? .move : .forbidden)
    }
    public func dropExited(info: DropInfo) { hover(false, info.location) }
    public func validateDrop(info: DropInfo) -> Bool { info.hasItemsConforming(to: types) }
    public func performDrop(info: DropInfo) -> Bool { accept(info.location, info.itemProviders(for: types)) }
}

public func target(_ view: Text, _ destination: Destination) -> some View {
    view.onDrop(of: destination.types, delegate: destination)
}
public func open(_ env: inout EnvironmentValues, _ action: OpenURLAction, _ url: URL) {
    env.openURL = action
    env.openURL(url)
}
public var path: WritableKeyPath<EnvironmentValues, OpenURLAction> { \EnvironmentValues.openURL }
public func erased(_ value: OpenURLAction) -> Any { value }
