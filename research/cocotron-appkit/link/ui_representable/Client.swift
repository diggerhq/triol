// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import HostingKit

public struct Label: NSViewRepresentable {
    public final class Coordinator {
        public var updates = 0
    }
    public let enabled: Bool
    public func makeCoordinator() -> Coordinator { Coordinator() }
    public func makeNSView(context: Context) -> NSView { NSView(frame: NSRect()) }
    public func updateNSView(_ nsView: NSView, context: Context) {
        context.coordinator.updates += 1
        nsView.isHidden = !enabled
    }
}

public struct Leaf: NSViewRepresentable {
    public func makeNSView(context: Context) -> NSView { NSView(frame: NSRect()) }
    public func updateNSView(_ nsView: NSView, context: Context) {
        nsView.needsDisplay = true
    }
}

public func traverse(_ inputs: _ViewInputs) -> Bool {
    let root = Label._makeView(view: _GraphValue(Label(enabled: true)), inputs: inputs)
    guard case .platform(let native) = root.node, let label = native as? Representation<Label> else { return false }
    let first = label.nativeView
    guard label.update(Label(enabled: false), inputs: inputs),
          label.nativeView === first, first.isHidden, label.mount.coordinator.updates == 2 else { return false }
    label.dismantle()
    guard !label.update(Label(enabled: true), inputs: inputs) else { return false }
    let list = Leaf._makeViewList(view: _GraphValue(Leaf()), inputs: _ViewListInputs(inputs))
    return list.items.count == 1 && Leaf._viewListCount(inputs: _ViewListCountInputs()) == 1
}
