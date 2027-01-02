// SPDX-License-Identifier: Apache-2.0
public import HostingKit

// A single owner keeps the coordinator alive until the view is dismantled.
// Update and teardown both run synchronously on the AppKit caller's thread.
public final class ViewMount<Native: NSView, Coordinator> {
    public let view: Native
    public let coordinator: Coordinator
    private var teardown: ((Native, Coordinator) -> Void)?

    public init(coordinator: Coordinator, make: (Coordinator) -> Native,
                dismantle: @escaping (Native, Coordinator) -> Void) {
        self.coordinator = coordinator
        view = make(coordinator)
        teardown = dismantle
    }

    @discardableResult public func update(_ apply: (Native, Coordinator) -> Void) -> Bool {
        guard teardown != nil else { return false }
        apply(view, coordinator)
        return true
    }

    public func dismantle() {
        guard let action = teardown else { return }
        teardown = nil
        action(view, coordinator)
    }

    deinit { dismantle() }
}
