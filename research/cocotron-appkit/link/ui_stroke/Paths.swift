// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if os(macOS)
import HostingKit
import ColorKit
public typealias LineCap = CGLineCap
public typealias LineJoin = CGLineJoin
#else
public enum LineCap: Int32 { case butt, round, square }
public enum LineJoin: Int32 { case miter, round, bevel }
#endif

@frozen public struct StrokeStyle {
    public var lineWidth: CGFloat
    public var lineCap: LineCap
    public var lineJoin: LineJoin
    public var miterLimit: CGFloat
    public var dash: [CGFloat]
    public var dashPhase: CGFloat

    public init(lineWidth: CGFloat = 1, lineCap: LineCap = .butt, lineJoin: LineJoin = .miter,
                miterLimit: CGFloat = 10, dash: [CGFloat] = [], dashPhase: CGFloat = 0) {
        self.lineWidth = lineWidth
        self.lineCap = lineCap
        self.lineJoin = lineJoin
        self.miterLimit = miterLimit
        self.dash = dash
        self.dashPhase = dashPhase
    }
}

public struct Vertex: Equatable {
    let x, y: Double
    public init(_ x: Double, _ y: Double) { self.x = x; self.y = y }
    static func + (a: Self, b: Self) -> Self { Self(a.x + b.x, a.y + b.y) }
    static func - (a: Self, b: Self) -> Self { Self(a.x - b.x, a.y - b.y) }
    static func * (a: Self, scale: Double) -> Self { Self(a.x * scale, a.y * scale) }
    func dot(_ v: Self) -> Double { x * v.x + y * v.y }
    func cross(_ v: Self) -> Double { x * v.y - y * v.x }
    var length: Double { dot(self).squareRoot() }
    var normal: Self { Self(-y, x) }
}

public protocol PathMask: ShapeMask {
    func contour(width: Double, height: Double) -> [Vertex]
}

extension Outline: PathMask {
    func contour(width: Double, height: Double) -> [Vertex] {
        var x = inset, y = inset
        var w = width - 2 * x, h = height - 2 * y
        guard w.isFinite, h.isFinite, w > 0, h > 0 else { return [] }
        let half = min(w, h) / 2
        let radii: [Double]
        switch kind {
        case .box: radii = [0, 0, 0, 0]
        case .round(let r): radii = Array(repeating: r - inset, count: 4)
        case .uneven(let r):
            radii = [r.topRight.native, r.bottomRight.native, r.bottomLeft.native, r.topLeft.native].map { $0 - inset }
        case .capsule, .circle:
            if case .circle = kind {
                x += w / 2 - half
                y += h / 2 - half
                w = 2 * half
                h = w
            }
            radii = Array(repeating: half, count: 4)
        }
        guard radii.allSatisfy({ $0.isFinite }) else { return [] }
        var vertices: [Vertex] = []
        func append(_ p: Vertex) { if vertices.last != p { vertices.append(p) } }
        let corners = [Vertex(x+w,y), Vertex(x+w,y+h), Vertex(x,y+h), Vertex(x,y)]
        var axis = Vertex(0, -1)
        for (corner, raw) in zip(corners, radii) {
            let r = min(half, max(0, raw))
            let center = corner - (axis + axis.normal) * r
            if r == 0 { append(corner) }
            else {
                // Project eight chord subdivisions onto each quarter circle.
                for i in 0...8 {
                    let v = axis * Double(8-i) + axis.normal * Double(i)
                    let norm = style == .continuous ? (v.x*v.x*v.x*v.x + v.y*v.y*v.y*v.y).squareRoot().squareRoot() : v.length
                    append(center + v * (r / norm))
                }
            }
            axis = axis.normal
        }
        if vertices.count > 1 && vertices.first == vertices.last { vertices.removeLast() }
        // Start boxes at the upper left and circles at three o'clock.
        if case .box = kind { vertices.insert(vertices.removeLast(), at: 0) }
        if case .circle = kind { vertices = Array(vertices.dropFirst(8)) + vertices.prefix(8) }
        return vertices + vertices.prefix(1)
    }
}

private func length(_ path: [Vertex]) -> Double {
    zip(path, path.dropFirst()).reduce(0) { $0 + ($1.1 - $1.0).length }
}

private func slice(_ path: [Vertex], _ from: Double, _ to: Double) -> [Vertex] {
    guard from < to else { return [] }
    var output: [Vertex] = []
    var cursor = 0.0
    for (a,b) in zip(path, path.dropFirst()) {
        let size = (b-a).length
        let end = cursor + size
        if size > 0 && end > from && cursor < to {
            if output.isEmpty { output.append(from <= cursor ? a : a + (b-a) * ((from-cursor)/size)) }
            output.append(to >= end ? b : a + (b-a) * ((to-cursor)/size))
        }
        cursor = end
        if cursor >= to { break }
    }
    return output
}

private func inside(_ p: Vertex, _ polygon: [Vertex]) -> Bool {
    guard var a = polygon.last, polygon.count >= 3 else { return false }
    var odd = false
    for b in polygon {
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x-a.x)*(p.y-a.y)/(b.y-a.y)+a.x { odd.toggle() }
        a = b
    }
    return odd
}

public struct _TrimmedShape<S: Shape> {
    let base: S
    let from, to: Double
}

extension _TrimmedShape: Shape, View, PathMask, ShapeMask where S.Mask: PathMask {
    public var mask: Self { self }
    public func contour(width: Double, height: Double) -> [Vertex] {
        guard from.isFinite, to.isFinite else { return [] }
        let path = base.mask.contour(width: width, height: height)
        let total = length(path)
        return slice(path, max(0, from)*total, min(1, to)*total)
    }
    public func contains(x: Double, y: Double, width: Double, height: Double) -> Bool {
        inside(Vertex(x,y), contour(width: width, height: height))
    }
}

private extension StrokeStyle {
    func runs(_ path: [Vertex]) -> [[Vertex]] {
        guard !dash.isEmpty else { return [path] }
        var pattern = dash.map { $0.native }
        guard pattern.allSatisfy({ $0.isFinite && $0 > 0 }), dashPhase.native.isFinite else { return [] }
        if pattern.count % 2 == 1 { pattern += pattern }
        let cycle = pattern.reduce(0,+)
        let total = length(path)
        guard cycle.isFinite, total.isFinite, total > 0 else { return [] }
        var phase = dashPhase.native.truncatingRemainder(dividingBy: cycle)
        if phase < 0 { phase += cycle }
        var cursor = -phase, i = 0
        var result: [[Vertex]] = []
        while cursor < total {
            guard i < 4096 else { return [] }
            let end = cursor + pattern[i % pattern.count]
            guard end > cursor else { return [] }
            if i % 2 == 0 && end > 0 {
                result.append(slice(path, max(0,cursor), min(total,end)))
            }
            cursor = end
            i += 1
        }
        if result.count > 1, path.first == path.last, result.first?.first == path.first,
           result.last?.last == path.last {
            let last = result.removeLast()
            result[0] = last.dropLast() + result[0]
        }
        return result
    }

    func covers(_ p: Vertex, _ path: [Vertex]) -> Bool {
        let radius = lineWidth.native / 2
        guard radius.isFinite, radius > 0, path.count >= 2 else { return false }
        let closed = path.first == path.last
        for i in 0..<(path.count-1) {
            let a = path[i], b = path[i+1], delta = b-a
            let n = delta.length
            guard n > 0 else { continue }
            let direction = delta * (1/n)
            let d = p-a
            let along = direction.dot(d)
            let square = !closed && lineCap == .square
            let start = square && i == 0 ? -radius : 0
            let end = square && i == path.count-2 ? n+radius : n
            if along >= start && along <= end && abs(direction.cross(d)) <= radius { return true }
            if !closed && i == 0 {
                if lineCap == .round && (d.length <= radius || (p-path.last!).length <= radius) { return true }
                continue
            }
            if lineJoin == .round {
                if d.length <= radius { return true }
                continue
            }
            let previous = a - path[i == 0 ? path.count-2 : i-1]
            guard previous.length > 0 else { continue }
            let incoming = previous * (1/previous.length)
            let turn = incoming.cross(direction)
            if abs(turn) < 1e-12 { continue }
            let side = turn > 0 ? -radius : radius
            let left = incoming.normal * side, right = direction.normal * side
            let tip = left + incoming * ((right-left).cross(direction)/turn)
            if lineJoin == .miter && tip.length <= radius*miterLimit.native {
                if inside(d, [Vertex(0,0), left, tip, right]) { return true }
            } else if inside(d, [Vertex(0,0), left, right]) { return true }
        }
        return false
    }
}

public struct _StrokedShape<S: Shape> {
    let base: S
    let style: StrokeStyle
}

extension _StrokedShape: Shape, View, ShapeMask where S.Mask: PathMask {
    public var mask: Self { self }
    public func contains(x: Double, y: Double, width: Double, height: Double) -> Bool {
        let path = base.mask.contour(width: width, height: height)
        return style.runs(path).contains { style.covers(Vertex(x,y), $0) }
    }
}

extension Shape where Mask: PathMask {
    public func trim(from: CGFloat = 0, to: CGFloat = 1) -> _TrimmedShape<Self> {
        .init(base: self, from: from.native, to: to.native)
    }
    public func stroke(style: StrokeStyle) -> _StrokedShape<Self> { .init(base: self, style: style) }
}
