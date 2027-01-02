// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if !os(macOS)
import struct Foundation.CGRect
#endif

// Ghostty inlines the default anchor `.rect(.bounds)`, so both anchor types
// are frozen around one retained reference and only the source is built.
@usableFromInline final class AnchorStorage {
    let rect: (Double, Double, Double, Double)?
    init(_ rect: (Double, Double, Double, Double)?) { self.rect = rect }
}

@frozen public struct Anchor<Value> {
    @usableFromInline let storage: AnchorStorage

    @frozen public struct Source {
        @usableFromInline let storage: AnchorStorage
    }
}

extension Anchor.Source where Value == CGRect {
    public static var bounds: Self { Self(storage: AnchorStorage(nil)) }
    public static func rect(_ r: CGRect) -> Self {
        #if os(macOS)
        let rect = (r.origin.x.native, r.origin.y.native, r.size.width.native, r.size.height.native)
        #else
        let rect = (Double(r.origin.x), Double(r.origin.y), Double(r.size.width), Double(r.size.height))
        #endif
        return Self(storage: AnchorStorage(rect))
    }
}

public enum PopoverAttachmentAnchor {
    case rect(Anchor<CGRect>.Source)
    case point(UnitPoint)
}

extension View {
    public func popover<Content: View>(isPresented: Binding<Bool>,
                                       attachmentAnchor: PopoverAttachmentAnchor = .rect(.bounds),
                                       arrowEdge: Edge = .top,
                                       content: @escaping () -> Content) -> some View {
        PopoverPresenter(source: self, isPresented: isPresented, anchor: attachmentAnchor,
                         edge: arrowEdge, content: { AnyView(content()) })
    }
}

// One presented popover in one snapshot. The host keeps it until the next one.
@_spi(Tirol) public final class PopoverPresentation {
    public let arrowEdge: Edge
    let anchor: PopoverAttachmentAnchor
    let isPresented: Binding<Bool>
    let content: () -> AnyView
    let environment: EnvironmentValues
    init(_ anchor: PopoverAttachmentAnchor, _ edge: Edge, _ isPresented: Binding<Bool>,
         _ content: @escaping () -> AnyView, _ environment: EnvironmentValues) {
        self.anchor = anchor
        arrowEdge = edge
        self.isPresented = isPresented
        self.content = content
        self.environment = environment
    }
    var id: AnyHashable { AnyHashable(ObjectIdentifier(self)) }
    public func dismiss() { isPresented.wrappedValue = false }
}

private enum Collector: EnvironmentKey {
    static var defaultValue: ((PopoverPresentation) -> Void)? { nil }
}

extension EnvironmentValues {
    @_spi(Tirol) public mutating func onPopover(_ collect: @escaping (PopoverPresentation) -> Void) {
        self[Collector.self] = collect
    }
}

// The source lays out unchanged. A presented popover marks the source's frame
// so the host can attach the popover to it after layout.
private struct PopoverPresenter<Source: View>: View {
    let source: Source
    let isPresented: Binding<Bool>
    let anchor: PopoverAttachmentAnchor
    let edge: Edge
    let content: () -> AnyView

    var body: Never { preconditionFailure("popover is a primitive") }

    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return _ViewOutputs(.failure(.depthLimit)) }
        let v = view.value
        let node = Source._makeView(view: _GraphValue(v.source), inputs: inputs).node
        guard v.isPresented.wrappedValue, let collect = inputs.environment[Collector.self] else {
            return _ViewOutputs(node)
        }
        var environment = inputs.environment
        // Content popovers are not collected by the window's session.
        environment[Collector.self] = nil
        let presentation = PopoverPresentation(v.anchor, v.edge, v.isPresented, v.content, environment)
        collect(presentation)
        return _ViewOutputs(.layout(.target(presentation.id), [node]))
    }

    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs([_makeView(view: view, inputs: inputs.view)])
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

// The rounded panel with its arrow on the side facing the anchor. `tip` is
// the arrow's position along that side, in the bubble's coordinates.
private struct Bubble: Shape {
    let side: Edge
    let tip: Double
    var mask: Mask { Mask(side: side, tip: tip) }

    struct Mask: ShapeMask {
        let side: Edge
        let tip: Double
        func contains(x: Double, y: Double, width: Double, height: Double) -> Bool {
            let d = PopoverWindow.arrow
            var (x0, y0, x1, y1) = (0.0, 0.0, width, height)
            // Distance into the arrow strip from the outer edge, and position along it.
            let depth, along: Double
            switch side {
            case .top: y0 = d; depth = y; along = x
            case .bottom: y1 -= d; depth = height - y; along = x
            case .leading: x0 = d; depth = x; along = y
            case .trailing: x1 -= d; depth = width - x; along = y
            }
            if depth < d { return abs(along - tip) <= depth }
            guard x >= x0, x < x1, y >= y0, y < y1 else { return false }
            let r = PopoverWindow.radius
            let cx = min(max(x, x0 + r), x1 - r), cy = min(max(y, y0 + r), y1 - r)
            return (x - cx) * (x - cx) + (y - cy) * (y - cy) <= r * r
        }
    }
}

private struct Chrome: View {
    let content: AnyView
    let side: Edge
    let tip: Double
    var body: some View {
        content
            .padding(Edge.Set(side), PopoverWindow.arrow)
            .background(Bubble(side: side, tip: tip).fill(BackgroundStyle()))
    }
}

private func opposite(_ edge: Edge) -> Edge {
    switch edge {
    case .top: return .bottom
    case .bottom: return .top
    case .leading: return .trailing
    case .trailing: return .leading
    }
}

// A popover placed in window coordinates, rendered with its chrome.
@_spi(Tirol) public struct PopoverWindow {
    static let arrow = 8.0, radius = 6.0
    public let presentation: PopoverPresentation
    public let x, y: Double
    // The anchor edge the popover attaches to, after flipping for room.
    public let edge: Edge
    public let image: ImagePlane
    public let buttons: [ButtonControl]
    public func contains(x px: Double, y py: Double) -> Bool {
        px >= x && py >= y && px < x + Double(image.width) && py < y + Double(image.height)
    }
}

@_spi(Tirol) public final class PopoverSession {
    public private(set) var windows: [PopoverWindow] = []
    public init() {}

    // Lays the window out, then places each presented popover next to its
    // anchor on the requested edge, flipping to the opposite edge when only
    // that one has room and sliding along the edge to stay in the window.
    public func update<V: View>(_ root: V, width: Double, height: Double,
                                environment: EnvironmentValues = .init(),
                                text: @escaping ([Text.Run]) -> ImagePlane?) -> Bool {
        windows = []
        var found: [PopoverPresentation] = []
        var environment = environment
        environment.onPopover { found.append($0) }
        let node = V._makeView(view: .init(root), inputs: .init(environment: environment)).node
        guard let fit = LayoutResult.fit(node, width: width, height: height, text: { runs, _, _ in
            text(runs).map { (Double($0.width), Double($0.height)) }
        }) else { return false }
        for presentation in found {
            guard let target = fit.targets.first(where: { $0.id == presentation.id }),
                  let window = place(presentation, target, width, height, text) else { return false }
            windows.append(window)
        }
        return true
    }

    private func place(_ p: PopoverPresentation, _ t: ScrollTarget, _ width: Double, _ height: Double,
                       _ text: @escaping ([Text.Run]) -> ImagePlane?) -> PopoverWindow? {
        var (ax, ay, aw, ah) = (t.x, t.y, t.width, t.height)
        switch p.anchor {
        case .rect(let source):
            if let (x, y, w, h) = source.storage.rect {
                guard x.isFinite, y.isFinite, w.isFinite, h.isFinite, w >= 0, h >= 0 else { return nil }
                (ax, ay, aw, ah) = (ax + x, ay + y, w, h)
            }
        case .point(let u):
            (ax, ay, aw, ah) = (ax + u.x.native * aw, ay + u.y.native * ah, 0, 0)
        }
        func raster(_ side: Edge, _ tip: Double, _ collect: ((ButtonControl) -> Void)?) -> ImagePlane? {
            var environment = p.environment
            if let collect { environment.onButton(collect) }
            return ImageRenderer(content: Chrome(content: p.content(), side: side, tip: tip))
                .raster(environment: environment, text: text)
        }
        let vertical = p.arrowEdge == .top || p.arrowEdge == .bottom
        guard let probe = raster(opposite(p.arrowEdge), 0, nil) else { return nil }
        let cw = Double(probe.width), ch = Double(probe.height)
        // Room on the requested side, and on the opposite one.
        func room(_ edge: Edge) -> Bool {
            switch edge {
            case .top: return ay - ch >= 0
            case .bottom: return ay + ah + ch <= height
            case .leading: return ax - cw >= 0
            case .trailing: return ax + aw + cw <= width
            }
        }
        let edge = !room(p.arrowEdge) && room(opposite(p.arrowEdge)) ? opposite(p.arrowEdge) : p.arrowEdge
        func slide(_ start: Double, _ size: Double, _ limit: Double) -> Double {
            max(0, min(start, limit - size))
        }
        // The arrow points at the anchor's center but keeps clear of the
        // corners; a side too short for that centers it.
        func aim(_ center: Double, _ side: Double) -> Double {
            let low = PopoverWindow.radius + PopoverWindow.arrow
            return side < 2 * low ? side / 2 : min(max(center, low), side - low)
        }
        let x, y, tip: Double
        if vertical {
            x = slide(ax + aw / 2 - cw / 2, cw, width)
            y = edge == .top ? ay - ch : ay + ah
            tip = aim(ax + aw / 2 - x, cw)
        } else {
            y = slide(ay + ah / 2 - ch / 2, ch, height)
            x = edge == .leading ? ax - cw : ax + aw
            tip = aim(ay + ah / 2 - y, ch)
        }
        var buttons: [ButtonControl] = []
        guard let image = raster(opposite(edge), tip, { buttons.append($0) }),
              image.width == probe.width, image.height == probe.height else { return nil }
        return PopoverWindow(presentation: p, x: x, y: y, edge: edge, image: image, buttons: buttons)
    }

    // A press inside a popover belongs to it. A press anywhere else closes
    // every popover and continues to the window.
    public func mouseDown(x: Double, y: Double) -> Bool {
        if windows.contains(where: { $0.contains(x: x, y: y) }) { return true }
        let closing = windows
        windows = []
        for window in closing { window.presentation.dismiss() }
        return false
    }

    // Escape closes the most recently presented popover.
    public func cancel() -> Bool {
        guard let last = windows.popLast() else { return false }
        last.presentation.dismiss()
        return true
    }
}
