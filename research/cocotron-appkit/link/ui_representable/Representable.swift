// SPDX-License-Identifier: Apache-2.0
public import HostingKit
import CoreGraphics

public struct ProposedViewSize {
    public var width: Double?
    public var height: Double?
    public init(width: Double?, height: Double?) {
        self.width = width
        self.height = height
    }
}

public struct _ProposedSize {
    public var proposal: ProposedViewSize
}

public struct _LayoutTraits {
    public var intrinsic: CGSize
    public var fitting: CGSize
}

public struct _PlatformViewRepresentableLayoutOptions {
    public var translatesAutoresizingMaskIntoConstraints: Bool
}

public enum _IdentifiedViewTree {
    case view(ObjectIdentifier)
}

public struct NSViewRepresentableContext<R: NSViewRepresentable> {
    public let coordinator: R.Coordinator
    public let environment: EnvironmentValues
    public let transaction: Transaction
}

public protocol NSViewRepresentable: View where Body == Never {
    associatedtype NSViewType: NSView
    associatedtype Coordinator = Void
    typealias Context = NSViewRepresentableContext<Self>
    func makeNSView(context: Context) -> NSViewType
    func updateNSView(_ nsView: NSViewType, context: Context)
    static func dismantleNSView(_ nsView: NSViewType, coordinator: Coordinator)
    func makeCoordinator() -> Coordinator
    func _identifiedViewTree(in nsView: NSViewType) -> _IdentifiedViewTree
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSViewType, context: Context) -> CGSize?
    func _overrideSizeThatFits(_ size: inout CGSize, in proposal: _ProposedSize, nsView: NSViewType)
    func _overrideLayoutTraits(_ traits: inout _LayoutTraits, for nsView: NSViewType)
    static func _modifyBridgedViewInputs(_ inputs: inout _ViewInputs)
    static var _invalidatesSizeOnConstraintChanges: Bool { get }
    static func _layoutOptions(_ nsView: NSViewType) -> _PlatformViewRepresentableLayoutOptions
}

extension NSViewRepresentable where Coordinator == Void {
    public func makeCoordinator() {}
}

extension NSViewRepresentable {
    public var body: Never { preconditionFailure("A represented NSView is a leaf") }

    public static func dismantleNSView(_ nsView: NSViewType, coordinator: Coordinator) {
        nsView.removeFromSuperview()
    }

    // nil delegates sizing to the native fitting-size path.
    public func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSViewType, context: Context) -> CGSize? {
        nil
    }

    public static func _layoutOptions(_ nsView: NSViewType) -> _PlatformViewRepresentableLayoutOptions {
        .init(translatesAutoresizingMaskIntoConstraints: nsView.translatesAutoresizingMaskIntoConstraints)
    }

    public func _identifiedViewTree(in nsView: NSViewType) -> _IdentifiedViewTree {
        .view(ObjectIdentifier(nsView))
    }

    public func _overrideLayoutTraits(_ traits: inout _LayoutTraits, for nsView: NSViewType) {
        traits.intrinsic = nsView.intrinsicContentSize
        traits.fitting = nsView.fittingSize
    }

    public func _overrideSizeThatFits(_ size: inout CGSize, in proposal: _ProposedSize, nsView: NSViewType) {
        if let w = proposal.proposal.width, w.isFinite { size.width = CGFloat(max(0, w)) }
        if let h = proposal.proposal.height, h.isFinite { size.height = CGFloat(max(0, h)) }
    }

    // The default bridge inherits the parent environment and traversal budget.
    public static func _modifyBridgedViewInputs(_ inputs: inout _ViewInputs) {}
    public static var _invalidatesSizeOnConstraintChanges: Bool { true }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        _ViewOutputs(.platform(Representation(view.value, inputs: inputs)))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

@_spi(Tirol) public protocol MountedView: AnyObject {
    var nativeView: NSView { get }
    func sizeThatFits(_ proposal: ProposedViewSize) -> CGSize
    func dismantle()
}

@_spi(Tirol) public final class Representation<R: NSViewRepresentable>: MountedView {
    public var nativeView: NSView { mount.view }
    public func dismantle() { mount.dismantle() }

    private var content: R
    private var context: R.Context
    public let mount: ViewMount<R.NSViewType, R.Coordinator>

    private static func context(_ inputs: _ViewInputs, _ coordinator: R.Coordinator) -> R.Context {
        var local = inputs
        R._modifyBridgedViewInputs(&local)
        return R.Context(coordinator: coordinator, environment: local.environment, transaction: .current)
    }

    public init(_ content: R, inputs: _ViewInputs) {
        self.content = content
        let initial = Self.context(inputs, content.makeCoordinator())
        context = initial
        mount = ViewMount(coordinator: initial.coordinator,
                          make: { _ in content.makeNSView(context: initial) },
                          dismantle: R.dismantleNSView)
        content.updateNSView(mount.view, context: initial)
    }

    public func update(_ next: R, inputs: _ViewInputs) -> Bool {
        mount.update { view, coordinator in
            content = next
            context = Self.context(inputs, coordinator)
            next.updateNSView(view, context: context)
        }
    }

    public func sizeThatFits(_ proposal: ProposedViewSize) -> CGSize {
        let view = mount.view
        if let size = content.sizeThatFits(proposal, nsView: view, context: context) { return size }
        var traits = _LayoutTraits(intrinsic: view.intrinsicContentSize, fitting: view.fittingSize)
        content._overrideLayoutTraits(&traits, for: view)
        var size = traits.fitting
        if traits.intrinsic.width >= 0 { size.width = traits.intrinsic.width }
        if traits.intrinsic.height >= 0 { size.height = traits.intrinsic.height }
        content._overrideSizeThatFits(&size, in: _ProposedSize(proposal: proposal), nsView: view)
        return size
    }
}
