// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if os(macOS)
import HostingKit
import ColorKit
#else
import class Foundation.Bundle
#endif

// Top-down, straight RGBA8 at one pixel per point.
public struct ImagePlane {
    public let width, height: Int
    public let bytes: [UInt8]

    public init?(width: Int, height: Int, bytes: [UInt8]) {
        guard (1...4096).contains(width), (1...4096).contains(height),
              bytes.count == width * height * 4 else { return nil }
        self.width = width
        self.height = height
        self.bytes = bytes
    }

    #if os(macOS)
    fileprivate init?(_ source: NSImage) {
        guard let rep = TirolRep(source) else { return nil }
        let w = Int(rep.pixelsWide), h = Int(rep.pixelsHigh)
        guard (1...4096).contains(w), (1...4096).contains(h) else { return nil }
        var pixels = [UInt8](repeating: 0, count: w*h*4)
        guard pixels.withUnsafeMutableBufferPointer({
            TirolRGBA(rep, $0.baseAddress!, Int32(w), Int32(h))
        }) == 1 else { return nil }
        self.init(width: w, height: h, bytes: pixels)
    }
    #endif
}

@frozen public struct Image: View {
    public enum ResizingMode { case tile, stretch }

    @usableFromInline final class Box {
        let load: () -> ImagePlane?
        let resize: (EdgeInsets, ResizingMode)?
        init(_ load: @escaping () -> ImagePlane?, _ resize: (EdgeInsets, ResizingMode)? = nil) {
            self.load = load
            self.resize = resize
        }
    }
    private let box: Box
    private init(_ box: Box) { self.box = box }
    public init(pixels: ImagePlane) { box = Box { pixels } }
    #if os(macOS)
    public init(nsImage: NSImage) { box = Box { ImagePlane(nsImage) } }
    #endif

    private init(name: String, bundle: Bundle?, symbol: Bool) {
        box = Box {
            #if os(macOS)
            guard !name.utf8.contains(0),
                  let image = name.withCString({ TirolLookup($0, bundle, symbol ? 1 : 0) }) else { return nil }
            return ImagePlane(image)
            #else
            return nil
            #endif
        }
    }
    public init(_ name: String, bundle: Bundle? = nil) {
        self.init(name: name, bundle: bundle, symbol: false)
    }
    public init(systemName: String) { self.init(name: systemName, bundle: nil, symbol: true) }
    public func resizable(capInsets: EdgeInsets = .init(_all: 0), resizingMode: ResizingMode = .stretch) -> Self {
        Self(Box(box.load, (capInsets, resizingMode)))
    }

    public var body: Never { preconditionFailure("image uses a bitmap leaf") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        let box = view.value.box
        guard let plane = box.load() else { return .init(.failure(.missingImage)) }
        return .init(.layout(.bitmap(.init(plane: plane, resize: box.resize)), []))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

public struct BitmapLeaf {
    let plane: ImagePlane
    let resize: (EdgeInsets, Image.ResizingMode)?

    func index(_ x: Double, _ y: Double, _ w: Double, _ h: Double) -> Int? {
        func axis(_ p: Double, _ target: Double, _ count: Int, _ a: Double, _ b: Double) -> Int? {
            let source = Double(count)
            guard a.isFinite, b.isFinite, a >= 0, b >= 0, a + b < source else { return nil }
            let scale = a + b > target ? target / (a + b) : 1
            let start = a * scale, end = target - b * scale
            let mapped: Double
            if p < start { mapped = p / scale }
            else if p >= end { mapped = source - (target - p) / scale }
            else if resize?.1 == .tile {
                mapped = a + (p - start).truncatingRemainder(dividingBy: source - a - b)
            } else {
                mapped = a + (p - start) / (end - start) * (source - a - b)
            }
            guard mapped.isFinite, mapped >= 0, mapped <= source else { return nil }
            return min(count - 1, Int(mapped))
        }
        let caps = resize?.0 ?? EdgeInsets(_all: 0)
        guard let i = axis(x,w,plane.width,caps.leading.native,caps.trailing.native),
              let j = axis(y,h,plane.height,caps.top.native,caps.bottom.native) else { return nil }
        return (j*plane.width+i)*4
    }
}

public struct Label<Title: View, Icon: View>: View {
    public let title: Title
    public let icon: Icon
    public init(title: () -> Title, icon: () -> Icon) {
        self.title = title()
        self.icon = icon()
    }
    public var body: some View { HStack(spacing: 4) { TupleView((icon, title)) } }
}

extension Label where Title == Text, Icon == Image {
    public init(_ titleKey: LocalizedStringKey, systemImage name: String) {
        self.init(title: { Text(titleKey) }, icon: { Image(systemName: name) })
    }
}

extension Optional: View where Wrapped: View {
    public var body: Never { preconditionFailure("optional content dispatches to its child") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard let value = view.value else { return .init(.group([])) }
        return Wrapped._makeView(view: .init(value), inputs: inputs)
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard let value = view.value else { return .init([]) }
        return Wrapped._makeViewList(view: .init(value), inputs: inputs)
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { nil }
}

public final class ImageRenderer<Content: View> {
    public var content: Content
    private var fonts = FontFiles()
    @_spi(Tirol) public func fontFiles(regular: String, bold: String) {
        fonts = FontFiles(regular: regular, bold: bold)
    }
    public init(content: Content) { self.content = content }

    #if os(macOS)
    public var nsImage: NSImage? {
        guard let plane = raster() else { return nil }
        return plane.bytes.withUnsafeBufferPointer {
            TirolImage($0.baseAddress!, Int32(plane.width), Int32(plane.height))
        }
    }
    #endif

    @_spi(Tirol) public func raster(width: Double? = nil, height: Double? = nil,
                                   environment: EnvironmentValues = .init(),
                                   text: (([Text.Run]) -> ImagePlane?)? = nil) -> ImagePlane? {
        let output = Content._makeView(view: .init(content), inputs: .init(environment: environment))
        var lines: [ImagePlane] = []
        guard let fit = LayoutResult.fit(output.node, width: width, height: height, text: { runs,_,_ in
            let measured: ImagePlane?
            if let text { measured = text(runs) }
            else { measured = fonts.render(runs, in: environment.colorScheme) }
            guard let line = measured else { return nil }
            lines.append(line)
            return (Double(line.width),Double(line.height))
        }),
              fit.width > 0, fit.height > 0, fit.width <= 4096, fit.height <= 4096 else { return nil }
        let w = Int(fit.width.rounded(.up)), h = Int(fit.height.rounded(.up))
        var bytes = [UInt8](repeating: 0, count: w*h*4)
        func byte(_ x: Double) -> UInt8 { UInt8(min(1,max(0,x))*255 + 0.5) }
        var pending = lines.makeIterator()
        for leaf in fit.leaves {
            let node: _ViewOutputs.Node
            if case .text = leaf.node {
                guard let plane = pending.next() else { return nil }
                node = .layout(.bitmap(.init(plane: plane, resize: nil)), [])
            } else { node = leaf.node }
            for j in 0..<h {
                for i in 0..<w {
                    let u = Double(i) + 0.5 - leaf.x, v = Double(j) + 0.5 - leaf.y
                    guard u >= 0, v >= 0, u < leaf.width, v < leaf.height,
                          leaf.visible(localX: u, localY: v) else { continue }
                    let rgba: (Double,Double,Double,Double)
                    switch node {
                    case .layout(.bitmap(let image), _):
                        guard let k = image.index(u,v,leaf.width,leaf.height) else { return nil }
                        let p = image.plane.bytes
                        rgba = (Double(p[k])/255, Double(p[k+1])/255, Double(p[k+2])/255, Double(p[k+3])/255)
                    case .color(let c): rgba = (c.red,c.green,c.blue,c.opacity)
                    case .layout(.shape(let paint), _):
                        guard let c = paint.sample(x: u,y: v,width: leaf.width,height: leaf.height) else { return nil }
                        rgba = (c.red,c.green,c.blue,c.opacity)
                    default: return nil
                    }
                    let k = (j*w+i)*4
                    let (r,g,b,a) = rgba
                    guard r.isFinite,g.isFinite,b.isFinite,a.isFinite else { return nil }
                    if a == 0 { continue }
                    let old = Double(bytes[k+3])/255 * (1-a)
                    let alpha = a + old
                    func mix(_ channel: Double, _ dst: UInt8) -> UInt8 {
                        byte((channel*a + Double(dst)/255*old)/alpha)
                    }
                    bytes[k] = mix(r,bytes[k])
                    bytes[k+1] = mix(g,bytes[k+1])
                    bytes[k+2] = mix(b,bytes[k+2])
                    bytes[k+3] = byte(alpha)
                }
            }
        }
        guard pending.next() == nil else { return nil }
        return ImagePlane(width: w, height: h, bytes: bytes)
    }
}
