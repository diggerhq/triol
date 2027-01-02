// SPDX-License-Identifier: Apache-2.0

// One instance per mounted region. Moving between its leaves is not an exit.
public final class PointerRegion {
    fileprivate let hover: ((Bool) -> Void)?
    fileprivate let menu: (() -> [ButtonControl])?

    fileprivate init(hover: ((Bool) -> Void)? = nil, menu: (() -> [ButtonControl])? = nil) {
        self.hover = hover
        self.menu = menu
    }
}

@frozen public struct _HoverRegionModifier: GeometryModifier {
    @usableFromInline let action: (Bool) -> Void
    @inlinable public init(action: @escaping (Bool) -> Void) { self.action = action }
    public func geometry() -> Geometry { .pointer(PointerRegion(hover: action)) }
}

// Covers the optional button in Ghostty's icon menu and adjacent button pairs.
@resultBuilder public enum PointerMenuBuilder {
    @inlinable public static func buildBlock<V: View>(_ view: V) -> V { view }
    public static func buildBlock<A: View, B: View>(_ a: A, _ b: B) -> TupleView<(A, B)> {
        TupleView((a, b))
    }
    public static func buildOptional<V: View>(_ view: V?) -> V? { view }
}

extension View {
    @inlinable public func onHover(perform action: @escaping (Bool) -> Void)
        -> ModifiedContent<Self, _HoverRegionModifier> {
        modifier(_HoverRegionModifier(action: action))
    }

    public func contextMenu<Items: View>(@PointerMenuBuilder menuItems: () -> Items) -> some View {
        modifier(ContextItems(items: menuItems()))
    }
}

private struct ContextItems<Items: View>: ViewModifier {
    let items: Items
    func body(content: Content) -> Never { preconditionFailure("primitive context menu") }

    func attach(_ content: _ViewOutputs, _ inputs: _ViewInputs) -> _ViewOutputs {
        let region = PointerRegion(menu: {
            var controls: [ButtonControl] = []
            var environment = inputs.environment
            environment.onButton { controls.append($0) }
            let menu = _ViewInputs(environment: environment, depth: inputs.depth)
            _ = Items._makeViewList(view: .init(items), inputs: .init(menu))
            return controls
        })
        return .init(.layout(.pointer(region), [content.node]))
    }

    static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                          body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        modifier.value.attach(body(inputs), inputs)
    }
    static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                              body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        .init(body(inputs).items.map { modifier.value.attach($0, inputs.view) })
    }
    static func _viewListCount(inputs: _ViewListCountInputs,
                               body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

// A host owns one session per layout snapshot. Exit before replacing it.
@_spi(Tirol) public final class PointerSession {
    private let layout: LayoutResult
    private var active: [PointerRegion] = []
    private var delivering = false
    private var pending: [PointerRegion]?
    private var buttons: [ButtonControl] = []

    public init(_ layout: LayoutResult) { self.layout = layout }

    private func path(_ x: Double, _ y: Double) -> [PointerRegion] {
        guard x.isFinite, y.isFinite else { return [] }
        func hit(_ leaves: [Placement], _ x: Double, _ y: Double) -> [PointerRegion] {
            guard let leaf = leaves.last(where: { $0.hitTest(x: x, y: y) }) else { return [] }
            // Effects flatten their children into a single painted leaf.
            // Interaction follows the untransformed layout, like hitTest.
            if case .layout(.composite(let layer), _) = leaf.node {
                return hit(layer.content, x - leaf.x, y - leaf.y) + leaf.pointers
            }
            return leaf.pointers
        }
        return hit(layout.leaves, x, y)
    }

    public func move(x: Double, y: Double) {
        update(path(x, y).filter { $0.hover != nil })
    }
    public func exit() { update([]) }

    // The inner modifier is appended first during layout.
    private func update(_ next: [PointerRegion]) {
        // A handler can synchronously request exit or another move.
        pending = next
        guard !delivering else { return }
        delivering = true
        defer { delivering = false }
        while let path = pending {
            pending = nil
            deliver(path)
        }
    }

    private func deliver(_ next: [PointerRegion]) {
        let previous = active
        active = next
        for old in previous where !next.contains(where: { $0 === old }) { old.hover?(false) }
        for new in next.reversed() where !previous.contains(where: { $0 === new }) { new.hover?(true) }
    }

    public var menuLabels: [_ViewOutputs.Node] { buttons.map { $0.snapshot().node } }

    @discardableResult public func secondaryClick(x: Double, y: Double) -> Bool {
        dismiss()
        for region in path(x, y) {
            if let menu = region.menu {
                buttons = menu()
                return !buttons.isEmpty
            }
        }
        return false
    }

    public func dismiss() { buttons = [] }

    @discardableResult public func select(_ index: Int) -> Bool {
        guard buttons.indices.contains(index) else { return false }
        let button = buttons[index]
        dismiss()
        button.press()
        button.release(inside: true)
        return true
    }
}
