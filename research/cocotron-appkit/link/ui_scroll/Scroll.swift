// SPDX-License-Identifier: Apache-2.0
import CoreGraphics

public enum Axis: Int8 {
    case horizontal = 1, vertical = 2
    @frozen public struct Set: OptionSet, Sendable {
        public let rawValue: Int8
        public init(rawValue: Int8) { self.rawValue = rawValue }
        public static var horizontal: Self { Self(rawValue: 1) }
        public static var vertical: Self { Self(rawValue: 2) }
    }
}

struct ScrollTarget {
    let id: AnyHashable
    var x, y: Double
    let width, height: Double
}

private struct Clip: ShapeMask {
    func contains(x: Double, y: Double, width: Double, height: Double) -> Bool {
        x >= 0 && y >= 0 && x < width && y < height
    }
}

public final class Viewport {
    let axes: Axis.Set
    init(_ axes: Axis.Set) { self.axes = axes }
    private var targets: [ScrollTarget] = []
    private var x = 0.0, y = 0.0
    private var width = 0.0, height = 0.0, extentX = 0.0, extentY = 0.0

    func place(_ part: LayoutResult, width w: Double?, height h: Double?) -> LayoutResult {
        targets = part.targets
        extentX = part.width
        extentY = part.height
        width = w ?? extentX
        height = h ?? extentY
        x = min(x, max(0, extentX - width))
        y = min(y, max(0, extentY - height))
        var leaves = part.leaves
        for i in leaves.indices {
            leaves[i].x -= x
            leaves[i].y -= y
            let leaf = leaves[i]
            leaves[i].clips.append(Region(mask: Clip(), dx: leaf.x, dy: leaf.y,
                                          width: width, height: height))
        }
        return LayoutResult(width: width, height: height, leaves: leaves, preferences: part.preferences)
    }

    func reveal(_ id: AnyHashable, anchor: UnitPoint?) -> Bool {
        guard let target = targets.first(where: { $0.id == id }) else { return false }
        if axes.contains(.horizontal) {
            x = scrollOffset(x, extent: extentX, viewport: width,
                             start: target.x, length: target.width, anchor: anchor?.x.native)
        }
        if axes.contains(.vertical) {
            y = scrollOffset(y, extent: extentY, viewport: height,
                             start: target.y, length: target.height, anchor: anchor?.y.native)
        }
        return true
    }
}

private final class Registry {
    private struct Entry { weak var viewport: Viewport? }
    private var entries: [Entry] = []
    func register(_ viewport: Viewport) {
        entries.removeAll { $0.viewport == nil }
        entries.append(Entry(viewport: viewport))
    }
    func reveal(_ id: AnyHashable, anchor: UnitPoint?) {
        for entry in entries where entry.viewport?.reveal(id, anchor: anchor) == true { return }
    }
}
private enum ReaderKey: EnvironmentKey {
    static var defaultValue: Registry? { nil }
}

public struct ScrollViewProxy {
    fileprivate let registry: Registry
    public func scrollTo<ID: Hashable>(_ id: ID, anchor: UnitPoint? = nil) {
        registry.reveal(AnyHashable(id), anchor: anchor)
    }
}

@frozen public struct ScrollViewReader<Content: View>: View {
    public let content: (ScrollViewProxy) -> Content
    public init(content: @escaping (ScrollViewProxy) -> Content) { self.content = content }
    public var body: Never { preconditionFailure("reader requires graph context") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let registry = Registry()
        var environment = inputs.environment
        environment[ReaderKey.self] = registry
        let child = view.value.content(ScrollViewProxy(registry: registry))
        return Content._makeView(view: .init(child), inputs: .init(environment: environment, depth: inputs.depth - 1))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

public struct ScrollView<Content: View>: View {
    public let axes: Axis.Set
    public let showsIndicators: Bool
    public let content: Content
    public init(_ axes: Axis.Set = .vertical, showsIndicators: Bool = true, content: () -> Content) {
        self.axes = axes
        self.showsIndicators = showsIndicators
        self.content = content()
    }
    public var body: Never { preconditionFailure("viewport requires a proposal") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let viewport = Viewport(view.value.axes)
        inputs.environment[ReaderKey.self]?.register(viewport)
        let child = Content._makeView(view: .init(view.value.content), inputs: inputs.child)
        return .init(.layout(.scroll(viewport), [child.node]))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

private struct Identified<Content: View>: View {
    let content: Content
    let id: AnyHashable
    var body: Never { preconditionFailure("ID is a layout annotation") }
    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let child = Content._makeView(view: .init(view.value.content), inputs: inputs.child)
        return .init(.layout(.target(view.value.id), [child.node]))
    }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}
extension View {
    public func id<ID: Hashable>(_ id: ID) -> some View { Identified(content: self, id: AnyHashable(id)) }
}
