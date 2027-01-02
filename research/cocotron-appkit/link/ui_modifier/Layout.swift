// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if os(macOS)
import HostingKit
#endif

public enum AxisLayout { case horizontal, vertical, overlay }

public enum Geometry {
    case offset(Double, Double)
    case frame(Double?, Double?, Alignment)
    case padding(Edge.Set, EdgeInsets)
    case flex(_FlexFrameLayout)
    case stack(AxisLayout, Alignment, Double)
}

@_spi(Tirol) public struct Placement {
    public let node: _ViewOutputs.Node
    public var x, y: Double
    public let width, height: Double
}

@_spi(Tirol) public struct LayoutResult {
    public let width, height: Double
    public var leaves: [Placement]

    private func placed(_ x: Double, _ y: Double) -> [Placement] {
        leaves.map { item in
            var moved = item
            moved.x += x
            moved.y += y
            return moved
        }
    }

    public typealias Measure = ([Text.Run], Double?, Double?) -> (Double, Double)?
    public static func fit(_ node: _ViewOutputs.Node, width: Double? = nil, height: Double? = nil,
                           text: Measure) -> Self? {
        func valid(_ x: Double?) -> Bool { x.map { $0.isFinite && $0 >= 0 } ?? true }
        guard valid(width), valid(height) else { return nil }
        func leaf(_ w: Double, _ h: Double) -> Self? {
            guard valid(w), valid(h) else { return nil }
            return Self(width: w, height: h, leaves: [Placement(node: node, x: 0, y: 0, width: w, height: h)])
        }
        switch node {
        case .failure: return nil
        case .text(let runs):
            guard let (w, h) = text(runs, width, height) else { return nil }
            return leaf(w, h)
        case .color: return leaf(width ?? 10, height ?? 10)
        #if os(macOS)
        case .platform(let mounted):
            let size = mounted.sizeThatFits(.init(width: width, height: height))
            return leaf(size.width.native, size.height.native)
        #endif
        case .group(let children):
            return fit(.layout(.stack(.overlay, .center, 0), children), width: width, height: height, text: text)
        case .layout(let rule, let children):
            if case .stack(let axis, let alignment, let spacing) = rule {
                guard spacing.isFinite else { return nil }
                var parts: [Self] = []
                var w = 0.0, h = 0.0
                for child in children {
                    guard let part = fit(child, width: axis == .horizontal ? nil : width,
                                         height: axis == .vertical ? nil : height, text: text) else { return nil }
                    let gap = parts.isEmpty ? 0 : spacing
                    w = axis == .horizontal ? w + gap + part.width : max(w, part.width)
                    h = axis == .vertical ? h + gap + part.height : max(h, part.height)
                    parts.append(part)
                }
                guard valid(w), valid(h) else { return nil }
                var leaves: [Placement] = []
                var cursor = 0.0
                for part in parts {
                    let x = axis == .horizontal ? cursor : alignment.dx(w - part.width)
                    let y = axis == .vertical ? cursor : alignment.dy(h - part.height)
                    leaves += part.placed(x, y)
                    cursor += spacing + (axis == .horizontal ? part.width : part.height)
                }
                return Self(width: w, height: h, leaves: leaves)
            }
            guard children.count == 1, let child = children.first else { return nil }
            func measure(_ w: Double?, _ h: Double?) -> Self? { fit(child, width: w, height: h, text: text) }
            func box(_ part: Self, _ w: Double, _ h: Double, _ alignment: Alignment) -> Self? {
                guard valid(w), valid(h) else { return nil }
                return Self(width: w, height: h, leaves: part.placed(alignment.dx(w - part.width), alignment.dy(h - part.height)))
            }
            switch rule {
            case .offset(let x, let y):
                guard x.isFinite, y.isFinite, let part = measure(width, height) else { return nil }
                return Self(width: part.width, height: part.height, leaves: part.placed(x, y))
            case .frame(let w, let h, let a):
                guard let part = measure(w ?? width, h ?? height) else { return nil }
                return box(part, w ?? part.width, h ?? part.height, a)
            case .padding(let edges, let i):
                let x = edges.contains(.leading) ? i.leading.native : 0
                let y = edges.contains(.top) ? i.top.native : 0
                let dx = x + (edges.contains(.trailing) ? i.trailing.native : 0)
                let dy = y + (edges.contains(.bottom) ? i.bottom.native : 0)
                guard dx.isFinite, dy.isFinite,
                      let part = measure(width.map { max(0, $0 - dx) }, height.map { max(0, $0 - dy) }),
                      valid(part.width + dx), valid(part.height + dy) else { return nil }
                return Self(width: part.width + dx, height: part.height + dy, leaves: part.placed(x, y))
            case .flex(let f):
                let lo = f.minWidth?.native ?? 0, hi = f.maxWidth?.native ?? .infinity
                let bottom = f.minHeight?.native ?? 0, top = f.maxHeight?.native ?? .infinity
                guard valid(lo), valid(bottom), hi >= lo, top >= bottom,
                      valid(f.idealWidth?.native), valid(f.idealHeight?.native) else { return nil }
                let w = (width ?? f.idealWidth?.native).map { max(lo, min(hi, $0)) }
                let h = (height ?? f.idealHeight?.native).map { max(bottom, min(top, $0)) }
                guard let part = measure(w, h) else { return nil }
                return box(part, max(lo, min(hi, f.maxWidth != nil ? w ?? part.width : part.width)),
                           max(bottom, min(top, f.maxHeight != nil ? h ?? part.height : part.height)), f.alignment)
            case .stack: return nil
            }
        }
    }
}
