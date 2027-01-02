// SPDX-License-Identifier: Apache-2.0
public import Combine

private struct ObjectSlot<T: ObservableObject>: Hashable {}

extension EnvironmentValues {
    fileprivate subscript<T: ObservableObject>(slot: ObjectSlot<T>) -> T? {
        get { self[object: T.self] }
        set { self[object: T.self] = newValue }
    }
}

extension ObservableObject {
    public static var environmentStore: WritableKeyPath<EnvironmentValues, Self?> {
        \EnvironmentValues.[ObjectSlot<Self>()]
    }
}

@_spi(Tirol) public struct HostingRoot<Content: View> {
    public var rootView: Content
    public var environment = EnvironmentValues()
    public init(_ rootView: Content) { self.rootView = rootView }
    public func snapshot() -> _ViewOutputs {
        Content._makeView(view: _GraphValue(rootView), inputs: _ViewInputs(environment: environment, depth: 64))
    }
}

#if os(macOS)
public import HostingKit

open class NSHostingView<Content: View>: NSView {
    private var host: HostingRoot<Content>

    public init(rootView: Content) {
        host = HostingRoot(rootView)
        super.init(frame: NSRect())
    }

    @available(*, unavailable, message: "A decoded host needs explicit root content")
    public required init?(coder: TirolHostingCoderRef) { return nil }

    public init?(coder: TirolHostingCoderRef, rootView: Content) {
        host = HostingRoot(rootView)
        super.init(coder: coder)
    }

    open var rootView: Content {
        get { host.rootView }
        set {
            host.rootView = newValue
            needsDisplay = true
        }
    }

    @_spi(Tirol) public func snapshot() -> _ViewOutputs { host.snapshot() }
}
#endif
